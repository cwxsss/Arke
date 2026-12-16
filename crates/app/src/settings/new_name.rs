//! Presets for the default name offered by the New commands.

use std::borrow::Cow;

use arke_core::path::{NameError, validate_file_name};
use rust_i18n::t;
use serde::{Deserialize, Serialize};

impl super::Settings {
    pub(crate) fn custom_folder_name(&self) -> Result<Option<&str>, NameError> {
        let text = self.new_folder_name.trim();
        if text.is_empty() {
            return Ok(None);
        }
        // Also validate imported settings. A name is one component, never a relative path.
        validate_file_name(text)?;
        let pattern = self.new_name_format.pattern(text);
        validate_file_name(&pattern)?;
        // Leave room for the longest suffix produced by unique_name.
        validate_file_name(&format!("{pattern} (99999)"))?;
        Ok(Some(text))
    }

    pub(crate) fn folder_base(&self) -> Cow<'_, str> {
        match self.custom_folder_name() {
            Ok(Some(name)) => Cow::Borrowed(name),
            Ok(None) | Err(_) => t!("ops.new_folder_name"),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum NewNameFormat {
    #[default]
    Plain,
    IsoDatePrefix,
    DatePrefix,
    ShortDatePrefix,
    DateTimePrefix,
    ShortDateTimePrefix,
    DateSuffix,
    ShortDateSuffix,
    DateTimeSuffix,
    ShortDateTimeSuffix,
}

impl NewNameFormat {
    pub(crate) const ALL: [Self; 10] = [
        Self::Plain,
        Self::IsoDatePrefix,
        Self::DatePrefix,
        Self::ShortDatePrefix,
        Self::DateTimePrefix,
        Self::ShortDateTimePrefix,
        Self::DateSuffix,
        Self::ShortDateSuffix,
        Self::DateTimeSuffix,
        Self::ShortDateTimeSuffix,
    ];

    pub(crate) fn pattern(self, base: &str) -> String {
        self.compose(base, "yyyy-MM-dd", "yyyyMMdd", "yyMMdd", "HHmmss")
    }

    /// The stem only. Numbering and the extension are added after formatting.
    pub(crate) fn stem(self, base: &str, [year, month, day, h, m, s]: [u16; 6]) -> String {
        self.compose(
            base,
            &format!("{year:04}-{month:02}-{day:02}"),
            &format!("{year:04}{month:02}{day:02}"),
            &format!("{:02}{month:02}{day:02}", year % 100),
            &format!("{h:02}{m:02}{s:02}"),
        )
    }

    /// Use the same separators in the settings menu and on disk. The localized base
    /// or a ShellNew template name is always literal, even if it contains date tokens.
    fn compose(self, base: &str, iso: &str, date: &str, short: &str, time: &str) -> String {
        match self {
            Self::Plain => base.to_owned(),
            Self::IsoDatePrefix => format!("{iso} {base}"),
            Self::DatePrefix => format!("{date}-{base}"),
            Self::ShortDatePrefix => format!("{short}-{base}"),
            Self::DateTimePrefix => format!("{date} {time}-{base}"),
            Self::ShortDateTimePrefix => format!("{short} {time}-{base}"),
            Self::DateSuffix => format!("{base}-{date}"),
            Self::ShortDateSuffix => format!("{base}-{short}"),
            Self::DateTimeSuffix => format!("{base}-{date} {time}"),
            Self::ShortDateTimeSuffix => format!("{base}-{short} {time}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::NewNameFormat;
    use crate::settings::{Settings, export_json, parse_export};

    #[test]
    fn custom_folder_names_survive_export_and_stay_in_the_parent() {
        let mut s = Settings {
            new_folder_name: "项目资料".into(),
            new_name_format: NewNameFormat::DateSuffix,
            ..Settings::default()
        };
        let imported = parse_export(&export_json(&s).unwrap()).unwrap();
        assert_eq!(
            imported.new_name_format.pattern(&imported.folder_base()),
            "项目资料-yyyyMMdd"
        );
        for invalid in ["", "  ", "..", "../test", r"foo\bar", "NUL", "a:b", "x."] {
            s.new_folder_name = invalid.to_owned();
            assert_eq!(s.folder_base(), rust_i18n::t!("ops.new_folder_name"));
        }
        s.new_folder_name = "x".repeat(250);
        assert!(s.custom_folder_name().is_err());
    }

    #[test]
    fn new_name_formats_match_their_patterns() {
        let expected = [
            ("Name", "Name"),
            ("yyyy-MM-dd Name", "2006-02-03 Name"),
            ("yyyyMMdd-Name", "20060203-Name"),
            ("yyMMdd-Name", "060203-Name"),
            ("yyyyMMdd HHmmss-Name", "20060203 040509-Name"),
            ("yyMMdd HHmmss-Name", "060203 040509-Name"),
            ("Name-yyyyMMdd", "Name-20060203"),
            ("Name-yyMMdd", "Name-060203"),
            ("Name-yyyyMMdd HHmmss", "Name-20060203 040509"),
            ("Name-yyMMdd HHmmss", "Name-060203 040509"),
        ];
        for (format, (pattern, name)) in NewNameFormat::ALL.into_iter().zip(expected) {
            assert_eq!(format.pattern("Name"), pattern);
            assert_eq!(format.stem("Name", [2006, 2, 3, 4, 5, 9]), name);
        }
    }

    #[test]
    fn new_name_formats_round_trip_and_unknown_values_keep_other_settings() {
        for new_name_format in NewNameFormat::ALL {
            let settings = Settings {
                new_name_format,
                ..Settings::default()
            };
            let saved = export_json(&settings).unwrap();
            assert_eq!(
                parse_export(&saved).unwrap().new_name_format,
                new_name_format
            );
        }
        for json in [
            r#"{"full_dates":true}"#,
            r#"{"full_dates":true,"new_name_format":"later"}"#,
        ] {
            let settings: Settings = serde_json::from_str(json).unwrap();
            assert_eq!(settings.new_name_format, NewNameFormat::Plain);
            assert!(settings.full_dates);
        }
    }
}
