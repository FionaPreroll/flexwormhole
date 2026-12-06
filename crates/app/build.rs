// SPDX-License-Identifier: GPL-3.0-only

fn main() {
    // Translations are compiled in (lang/<code>/LC_MESSAGES/*.po), so the app
    // needs no files at run time. No translation contexts: the same .po file
    // also serves the texts of the Rust code (src/i18n.rs).
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations("lang")
        .with_default_translation_context(slint_build::DefaultTranslationContext::None);
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint UI failed to compile");
}
