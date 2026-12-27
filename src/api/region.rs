//! Content-region resolution for signed-out InnerTube discovery requests
//! (Signed-out Home Feed — Part A).
//!
//! Contract:
//! - [`normalize_region`] is the single validator: a manual override or a
//!   detected system country is only ever used when it is an officially
//!   assigned ISO 3166-1 alpha-2 code (case-insensitive; `UK` is accepted as
//!   the well-known alias for `GB`, which some Win32 geo answers report).
//! - [`detect_system_region`] finds the system country: on Windows via the
//!   native `GetUserDefaultGeoName` Win32 API, on other platforms from the
//!   regional locale environment (`LC_ALL`, `LC_MESSAGES`, `LANG`, `LC_CTYPE`
//!   in that order — e.g. `en_IN.UTF-8` resolves to `IN`).
//! - [`resolve_region`] applies the precedence: validated manual override,
//!   then detected system country, then the safe `US` fallback.
//!
//! No GPS, external IP-geolocation service or additional server is involved.

/// The safe fallback region used when detection fails or is rejected.
pub const FALLBACK_REGION: &str = "US";

/// The officially assigned ISO 3166-1 alpha-2 country codes (249 entries).
/// Anything not on this list (including UN M.49 numeric codes such as `244`)
/// is rejected so a corrupted value can never reach the `gl` parameter.
const ISO_3166_1_ALPHA_2: [&str; 249] = [
    "AD", "AE", "AF", "AG", "AI", "AL", "AM", "AO", "AQ", "AR", "AS", "AT", "AU", "AW", "AX", "AZ",
    "BA", "BB", "BD", "BE", "BF", "BG", "BH", "BI", "BJ", "BL", "BM", "BN", "BO", "BQ", "BR", "BS",
    "BT", "BV", "BW", "BY", "BZ", "CA", "CC", "CD", "CF", "CG", "CH", "CI", "CK", "CL", "CM", "CN",
    "CO", "CR", "CU", "CV", "CW", "CX", "CY", "CZ", "DE", "DJ", "DK", "DM", "DO", "DZ", "EC", "EE",
    "EG", "EH", "ER", "ES", "ET", "FI", "FJ", "FK", "FM", "FO", "FR", "GA", "GB", "GD", "GE", "GF",
    "GG", "GH", "GI", "GL", "GM", "GN", "GP", "GQ", "GR", "GS", "GT", "GU", "GW", "GY", "HK", "HM",
    "HN", "HR", "HT", "HU", "ID", "IE", "IL", "IM", "IN", "IO", "IQ", "IR", "IS", "IT", "JE", "JM",
    "JO", "JP", "KE", "KG", "KH", "KI", "KM", "KN", "KP", "KR", "KW", "KY", "KZ", "LA", "LB", "LC",
    "LI", "LK", "LR", "LS", "LT", "LU", "LV", "LY", "MA", "MC", "MD", "ME", "MF", "MG", "MH", "MK",
    "ML", "MM", "MN", "MO", "MP", "MQ", "MR", "MS", "MT", "MU", "MV", "MW", "MX", "MY", "MZ", "NA",
    "NC", "NE", "NF", "NG", "NI", "NL", "NO", "NP", "NR", "NU", "NZ", "OM", "PA", "PE", "PF", "PG",
    "PH", "PK", "PL", "PM", "PN", "PR", "PS", "PT", "PW", "PY", "QA", "RE", "RO", "RS", "RU", "RW",
    "SA", "SB", "SC", "SD", "SE", "SG", "SH", "SI", "SJ", "SK", "SL", "SM", "SN", "SO", "SR", "SS",
    "ST", "SV", "SX", "SY", "SZ", "TC", "TD", "TF", "TG", "TH", "TJ", "TK", "TL", "TM", "TN", "TO",
    "TR", "TT", "TV", "TW", "TZ", "UA", "UG", "UM", "US", "UY", "UZ", "VA", "VC", "VE", "VG", "VI",
    "VN", "VU", "WF", "WS", "YE", "YT", "ZA", "ZM", "ZW",
];

/// Validates and normalizes one candidate region into its canonical
/// uppercase ISO 3166-1 alpha-2 form. Returns `None` for anything that is not
/// an assigned code: wrong length, digits, punctuation, unknown letters, or
/// empty/whitespace input.
pub fn normalize_region(input: &str) -> Option<String> {
    let trimmed = input.trim();
    // `UK` is an exceptionally reserved alias for `GB`; some Windows geo
    // answers report it, so it is folded into the assigned `GB`.
    if trimmed.eq_ignore_ascii_case("UK") {
        return Some("GB".to_owned());
    }
    if trimmed.len() != 2 || !trimmed.bytes().all(|b| b.is_ascii_alphabetic()) {
        return None;
    }
    let upper = trimmed.to_ascii_uppercase();
    ISO_3166_1_ALPHA_2
        .contains(&upper.as_str())
        .then_some(upper)
}

/// Extracts a validated region from a `GetUserDefaultGeoName` round-trip.
/// `ret` is the Win32 return value (the number of characters copied including
/// the NUL terminator on success; the required buffer size when too small; 0
/// on failure). Unmapped numeric UN M.49 answers (e.g. `244`) and failed or
/// truncated calls yield `None`.
#[cfg(any(windows, test))]
fn geo_name_from_utf16(buf: &[u16], ret: i32) -> Option<String> {
    if ret <= 0 || ret as usize > buf.len() {
        return None;
    }
    let end = ret as usize;
    let len = buf[..end].iter().position(|&c| c == 0).unwrap_or(end);
    normalize_region(&String::from_utf16_lossy(&buf[..len]))
}

#[cfg(windows)]
mod native {
    // https://learn.microsoft.com/windows/win32/api/winnls/nf-winnls-getuserdefaultgeoname
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultGeoName(geo_name: *mut u16, geo_name_count: i32) -> i32;
    }

    /// The user's configured region ("Region" setting) as an ISO 3166-1
    /// alpha-2 code, e.g. Windows region India resolves to `IN`.
    pub(super) fn user_default_geo_name() -> Option<String> {
        const BUF: i32 = 16;
        let mut buf = [0u16; BUF as usize];
        // SAFETY: `buf` is a valid `BUF`-sized UTF-16 buffer; the API writes at
        // most `BUF` code units into it and NUL-terminates on success.
        let ret = unsafe { GetUserDefaultGeoName(buf.as_mut_ptr(), BUF) };
        super::geo_name_from_utf16(&buf, ret)
    }
}

#[cfg(windows)]
fn system_region_windows() -> Option<String> {
    native::user_default_geo_name()
}

/// Parses one locale value into a region: `en_IN.UTF-8` / `en_IN` / `de_DE@euro`
/// resolve to `IN` / `IN` / `DE`; `C`, `POSIX`, `C.UTF-8` and region-less
/// locales (`en`) have no region and yield `None`.
#[cfg(any(not(windows), test))]
fn region_from_locale(value: &str) -> Option<String> {
    let base = value.trim();
    if base.is_empty() || base.eq_ignore_ascii_case("C") || base.eq_ignore_ascii_case("POSIX") {
        return None;
    }
    let without_modifier = base.split('@').next().unwrap_or(base);
    let lang_region = without_modifier
        .split('.')
        .next()
        .unwrap_or(without_modifier);
    let mut parts = lang_region.split('_');
    let _language = parts.next()?;
    let region = parts.next()?;
    if parts.next().is_some() {
        // Script-tagged forms such as `zh_Hans_CN` are not regional locales.
        return None;
    }
    normalize_region(region)
}

#[cfg(not(windows))]
fn system_region_from_locale_env() -> Option<String> {
    // glibc-style priority: the strongest override first; the first value that
    // actually carries a region wins.
    for key in ["LC_ALL", "LC_MESSAGES", "LANG", "LC_CTYPE"] {
        if let Some(value) = std::env::var_os(key)
            && let Some(region) = region_from_locale(&value.to_string_lossy())
        {
            return Some(region);
        }
    }
    None
}

/// Detects the system country for the current platform:
/// Windows uses the native `GetUserDefaultGeoName` Win32 API; other platforms
/// use the regional locale where available. `None` means detection failed and
/// the caller must fall back to [`FALLBACK_REGION`].
pub fn detect_system_region() -> Option<String> {
    #[cfg(windows)]
    {
        system_region_windows()
    }
    #[cfg(not(windows))]
    {
        system_region_from_locale_env()
    }
}

/// Applies the region precedence for InnerTube signed-out requests: a validated
/// manual override wins over the detected system country, and anything invalid
/// or undetected falls back safely to [`FALLBACK_REGION`].
pub fn resolve_region(manual: Option<&str>, detected: Option<&str>) -> String {
    manual
        .and_then(normalize_region)
        .or_else(|| detected.and_then(normalize_region))
        .unwrap_or_else(|| FALLBACK_REGION.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_region_accepts_assigned_codes_case_insensitively() {
        assert_eq!(normalize_region("IN"), Some("IN".to_owned()));
        assert_eq!(normalize_region(" in "), Some("IN".to_owned()));
        assert_eq!(normalize_region("us"), Some("US".to_owned()));
        assert_eq!(normalize_region("De"), Some("DE".to_owned()));
        assert_eq!(normalize_region("GB"), Some("GB".to_owned()));
        // The exceptionally reserved alias folds onto the assigned code.
        assert_eq!(normalize_region("UK"), Some("GB".to_owned()));
        assert_eq!(normalize_region("uk"), Some("GB".to_owned()));
    }

    #[test]
    fn normalize_region_rejects_unassigned_or_malformed_values() {
        for bad in [
            "", "   ", "USA", "U", "1N", "24", "244", "I N", "IN;", "ZZ", "XX", "AA", "Q", "I\nN",
            "ü", "0", "999",
        ] {
            assert_eq!(
                normalize_region(bad),
                None,
                "expected {bad:?} to be rejected"
            );
        }
        // Surrounding whitespace is trimmed by design (config-file values).
        assert_eq!(normalize_region(" IN \n"), Some("IN".to_owned()));
    }

    #[test]
    fn every_assigned_code_round_trips() {
        for code in ISO_3166_1_ALPHA_2 {
            assert_eq!(normalize_region(code).as_deref(), Some(code));
        }
        assert_eq!(ISO_3166_1_ALPHA_2.len(), 249);
        // Unassigned neighbours of assigned codes stay rejected.
        assert_eq!(normalize_region("AA"), None);
        assert_eq!(normalize_region("ZZ"), None);
    }

    #[test]
    fn region_from_locale_maps_regional_locales_only() {
        assert_eq!(region_from_locale("en_IN.UTF-8"), Some("IN".to_owned()));
        assert_eq!(region_from_locale("en_IN"), Some("IN".to_owned()));
        assert_eq!(region_from_locale("de_DE@euro"), Some("DE".to_owned()));
        assert_eq!(region_from_locale("zh_CN.utf8"), Some("CN".to_owned()));
        assert_eq!(region_from_locale("  pt_BR.UTF-8  "), Some("BR".to_owned()));
        assert_eq!(region_from_locale("C"), None);
        assert_eq!(region_from_locale("POSIX"), None);
        assert_eq!(region_from_locale("C.UTF-8"), None);
        assert_eq!(region_from_locale("en"), None);
        assert_eq!(region_from_locale(""), None);
        assert_eq!(
            region_from_locale("xx_YY"),
            None,
            "unassigned regions are rejected"
        );
        // Script-tagged forms are not regional locales.
        assert_eq!(region_from_locale("zh_Hans_CN"), None);
    }

    #[test]
    fn geo_name_from_utf16_extracts_valid_geo_names_only() {
        // Valid alpha-2 answer "IN" (NUL-terminated, ret includes the NUL).
        let mut buf = [0u16; 16];
        for (i, u) in "IN".encode_utf16().enumerate() {
            buf[i] = u;
        }
        assert_eq!(geo_name_from_utf16(&buf, 3), Some("IN".to_owned()));
        // Unmapped numeric UN M.49 answer -> not a region -> fallback signal.
        for (i, u) in "244".encode_utf16().enumerate() {
            buf[i] = u;
        }
        buf[3] = 0;
        assert_eq!(geo_name_from_utf16(&buf, 4), None);
        // Failed call (ret 0) and truncated/too-small answers.
        assert_eq!(geo_name_from_utf16(&buf, 0), None);
        assert_eq!(geo_name_from_utf16(&buf, -1), None);
        assert_eq!(geo_name_from_utf16(&buf, 99), None);
        // The UK alias folds to GB exactly as the Win32 answer would.
        for (i, u) in "UK".encode_utf16().enumerate() {
            buf[i] = u;
        }
        buf[2] = 0;
        assert_eq!(geo_name_from_utf16(&buf, 3), Some("GB".to_owned()));
    }

    #[test]
    fn resolve_region_applies_manual_detected_then_fallback() {
        assert_eq!(resolve_region(Some("IN"), Some("DE")), "IN");
        assert_eq!(resolve_region(Some("in"), Some("DE")), "IN");
        // An invalid manual override is ignored, not partially applied.
        assert_eq!(resolve_region(Some("XX"), Some("DE")), "DE");
        assert_eq!(resolve_region(Some("USA"), None), FALLBACK_REGION);
        assert_eq!(resolve_region(None, Some("IN")), "IN");
        assert_eq!(resolve_region(None, Some("244")), FALLBACK_REGION);
        assert_eq!(resolve_region(None, None), FALLBACK_REGION);
        assert_eq!(resolve_region(None, Some("")), FALLBACK_REGION);
    }
}
