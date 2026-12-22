//! Shared i18n helpers reading the existing `crates/aitoolplus-ui/locales/ui.yml`
//! loaded by `rust_i18n::i18n!` at the crate root.

pub use aitoolplus_core::settings::Language;
use aitoolplus_core::settings::system_is_chinese;
use nsh_core::prelude::SharedString;

pub fn is_zh(lang: Language) -> bool {
    match lang {
        Language::Zh => true,
        Language::En => false,
        Language::System => system_is_chinese(),
    }
}

pub fn locale_code(lang: Language) -> &'static str {
    if is_zh(lang) { "zh-CN" } else { "en" }
}

/// Look up a translation key from `ui.yml`, falling back to the key itself.
pub fn tr(lang: Language, key: &str) -> SharedString {
    let loc = locale_code(lang);
    crate::_rust_i18n_try_translate(loc, key)
        .map(|v| SharedString::from(v.into_owned()))
        .unwrap_or_else(|| SharedString::from(key.to_owned()))
}

/// Inline bilingual fallback helper for dynamic/computed labels.
pub fn raw(lang: Language, zh: &str, en: &str) -> SharedString {
    if is_zh(lang) {
        SharedString::from(zh.to_owned())
    } else {
        SharedString::from(en.to_owned())
    }
}
